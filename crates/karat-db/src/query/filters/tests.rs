//! Uji unit filter (FR-DB-3): SQL hasil `get_query` terhadap meta uji ([`TestEnv`], Administrator kecuali disebut),
//! dibandingkan dengan SQL yang ditangkap dari oracle (`frappe.qb.get_query(...).walk()`, docs/m2/query.md 4 dan
//! probe tahap S7). Teks SQL sea-query berbeda gaya dari pypika (spasi, `?`), semantiknya sama.

#![allow(clippy::unwrap_used)]

use super::super::engine::{Access, GetQuery, get_query};
use super::super::testenv::TestEnv;
use super::super::{QueryError, QueryMode};
use indexmap::IndexMap;
use karat_core::{DocMeta, ExcType, FrappeError, MetaRow, Value as V};
use serde_json::{Value as Json, json};

fn row(doctype: &str, pairs: &[(&str, V)]) -> MetaRow {
    let mut v = IndexMap::new();
    for (k, val) in pairs {
        v.insert((*k).to_owned(), val.clone());
    }
    MetaRow::new(doctype, v)
}

/// Meta uji: field `(fieldname, fieldtype, options)`, DocPerm System Manager read permlevel 0.
fn meta(name: &str, fields: &[(&str, &str, &str)], istable: bool) -> DocMeta {
    let mut m = DocMeta::new(name);
    if istable {
        m.set_attr("istable", V::Int(1));
    }
    for (f, ft, opt) in fields {
        // `options` kosong tersimpan NULL di `tabDocField` (field fixture tanpa options).
        let options = if opt.is_empty() {
            V::Null
        } else {
            V::from(*opt)
        };
        m.fields.push(row(
            "DocField",
            &[
                ("fieldname", V::from(*f)),
                ("fieldtype", V::from(*ft)),
                ("options", options),
                ("permlevel", V::Int(0)),
            ],
        ));
    }
    if !istable {
        m.permissions.push(row(
            "DocPerm",
            &[
                ("role", V::from("System Manager")),
                ("permlevel", V::Int(0)),
                ("read", V::Int(1)),
            ],
        ));
    }
    m
}

fn metas() -> Vec<DocMeta> {
    vec![
        meta(
            "KT Simple",
            &[
                ("title", "Data", ""),
                ("qty", "Int", ""),
                ("rate", "Currency", ""),
                ("status", "Select", "Open\nClosed"),
                ("posting_date", "Date", ""),
                ("start_time", "Time", ""),
                ("posting_dt", "Datetime", ""),
                ("duration", "Duration", ""),
                ("user", "Link", "User"),
                ("notes", "Text Editor", ""),
            ],
            false,
        ),
        meta(
            "KT Parent",
            &[
                ("title", "Data", ""),
                ("simple", "Link", "KT Simple"),
                ("items", "Table", "KT Child"),
                ("total", "Currency", ""),
            ],
            false,
        ),
        meta(
            "KT Child",
            &[("item", "Data", ""), ("qty", "Float", "")],
            true,
        ),
        meta(
            "User",
            &[("full_name", "Data", ""), ("enabled", "Check", "")],
            false,
        ),
        meta("DocType", &[("module", "Link", "Module Def")], false),
    ]
}

/// `get_query` dengan `filters`/`or_filters` pada `doctype` (fields `name`, tanpa ORDER BY).
async fn query(
    env: &mut TestEnv,
    doctype: &str,
    mode: QueryMode,
    filters: Json,
    or_filters: Json,
) -> Result<(String, Vec<V>), QueryError> {
    let fields = json!(["name"]);
    let empty = json!("");
    let mut q = GetQuery::new(doctype, &fields);
    q.order_by = Some(&empty);
    q.mode = mode;
    if !filters.is_null() {
        q.filters = Some(&filters);
    }
    if !or_filters.is_null() {
        q.or_filters = Some(&or_filters);
    }
    let built = get_query(&q, env).await?;
    Ok(built.build()?)
}

/// WHERE hasil (tanpa `SELECT ... WHERE `) dan nilai bind.
async fn where_of(doctype: &str, mode: QueryMode, filters: Json) -> (String, Vec<V>) {
    let mut env = TestEnv::new(metas());
    let (sql, v) = query(&mut env, doctype, mode, filters, Json::Null)
        .await
        .unwrap();
    let w = sql.split_once(" WHERE ").map_or("", |(_, w)| w).to_owned();
    (w, v)
}

async fn compat(filters: Json) -> (String, Vec<V>) {
    where_of("KT Simple", QueryMode::Compat, filters).await
}

async fn qb(filters: Json) -> (String, Vec<V>) {
    where_of("KT Simple", QueryMode::Qb, filters).await
}

/// Error `get_query` sebagai exception Frappe (kelas, `str(e)`).
async fn err_on(doctype: &str, filters: Json) -> FrappeError {
    let mut env = TestEnv::new(metas());
    match query(
        &mut env,
        doctype,
        QueryMode::Qb,
        filters.clone(),
        Json::Null,
    )
    .await
    {
        Err(e) => FrappeError::from(e),
        Ok(sql) => panic!("tidak error: {filters} -> {sql:?}"),
    }
}

async fn err(filters: Json) -> FrappeError {
    err_on("KT Simple", filters).await
}

fn s(x: &str) -> V {
    V::from(x)
}

#[tokio::test]
async fn bentuk_filter_setara() {
    let expect = ("`status` = ?".to_owned(), vec![s("Open")]);
    for f in [
        json!([["KT Simple", "status", "=", "Open"]]),
        json!([["KT Simple", "status", "=", "Open", "diabaikan"]]),
        json!([["status", "=", "Open"]]),
        json!({"status": "Open"}),
        json!({"status": ["=", "Open"]}),
        json!(["status", "=", "Open"]),
        json!([["status", "Open"]]),
        json!([{"status": "Open"}]),
    ] {
        assert_eq!(qb(f).await, expect);
    }
    // Filter tunggal 4 elemen: `filters[1]` bukan operator -> list nama.
    assert_eq!(
        qb(json!(["KT Simple", "qty", ">", 1])).await,
        (
            "`name` IN (?, ?, ?, ?)".to_owned(),
            vec![s("KT Simple"), s("qty"), s(">"), V::Int(1)]
        )
    );
    assert_eq!(
        qb(json!(["a", 1, true])).await.1,
        vec![s("a"), V::Int(1), V::Int(1)]
    );
    assert_eq!(qb(json!("x")).await, ("`name` = ?".into(), vec![s("x")]));
    assert_eq!(qb(json!(true)).await.1, vec![V::Int(1)]);
    assert_eq!(qb(json!({})).await.0, "");
    assert_eq!(qb(json!([])).await.0, "");
    // `previous` bukan kunci OPERATOR_MAP: list tiga elemen menjadi list nama.
    assert_eq!(
        qb(json!(["creation", "previous", "1 week"])).await.0,
        "`name` IN (?, ?, ?)"
    );
}

#[tokio::test]
async fn nilai_bool_dict_dan_none() {
    assert_eq!(
        qb(json!({"qty": true, "title": {"a": 1}})).await,
        (
            "`qty` = ? AND `title` = ?".into(),
            vec![V::Int(1), s("{\n \"a\": 1\n}")]
        )
    );
    assert_eq!(qb(json!([["title", "=", null]])).await.0, "`title` IS NULL");
    assert_eq!(
        qb(json!([
            ["title", "!=", null],
            ["qty", "!=", null],
            ["posting_date", "!=", null]
        ]))
        .await,
        (
            "`title` <> ? AND `qty` <> ? AND `posting_date` <> ?".into(),
            vec![s(""), V::Int(0), s("0001-01-01")]
        )
    );
    assert_eq!(qb(json!([["qty", "/", null]])).await.0, "`qty` IS NULL");
}

#[tokio::test]
async fn ifnull_compat() {
    assert_eq!(
        compat(json!([["title", "=", ""]])).await,
        ("`title` IS NULL OR `title` = ?".into(), vec![s("")])
    );
    assert_eq!(
        compat(json!([["title", "!=", "x"]])).await,
        ("IFNULL(`title`, ?) <> ?".into(), vec![s(""), s("x")])
    );
    assert_eq!(compat(json!([["title", "!=", ""]])).await.0, "`title` <> ?");
    assert_eq!(compat(json!([["qty", "!=", 1]])).await.0, "`qty` <> ?");
    assert_eq!(
        compat(json!([["posting_date", "<", "2026-01-01"]])).await,
        (
            "IFNULL(`posting_date`, ?) < ?".into(),
            vec![s("0001-01-01"), s("2026-01-01")]
        )
    );
    assert_eq!(
        compat(json!([["start_time", "<", "12:00"]])).await.1,
        vec![s("00:00:00"), s("12:00")]
    );
    assert_eq!(
        compat(json!([["posting_date", ">", "2026-01-01"]])).await.0,
        "`posting_date` > ?"
    );
    assert_eq!(
        compat(json!([["creation", "<", "2026-12-07"]])).await.0,
        "`creation` < ?"
    );
    assert_eq!(
        compat(json!([["title", "like", "%A%"]])).await.0,
        "`title` LIKE ?"
    );
    assert_eq!(
        compat(json!([["title", "not like", "A%"]])).await.0,
        "IFNULL(`title`, ?) NOT LIKE ?"
    );
    // Duration nullable dan fallback '' (bukan numerik di `_get_ifnull_fallback`).
    assert_eq!(
        compat(json!([["duration", "!=", 3600]])).await,
        (
            "IFNULL(`duration`, ?) <> ?".into(),
            vec![s(""), V::Int(3600)]
        )
    );
    // Nama field setelah titik terakhir tanpa membuang backtick: meta tidak ketemu, fallback ''.
    assert_eq!(
        compat(json!([["`tabKT Simple`.`qty`", "!=", 1]])).await,
        ("IFNULL(`qty`, ?) <> ?".into(), vec![s(""), V::Int(1)])
    );
    assert_eq!(
        compat(json!([["status", "not in", ["a", null]]])).await,
        (
            "IFNULL(`status`, ?) NOT IN (?, ?)".into(),
            vec![s(""), s("a"), s("")]
        )
    );
    assert_eq!(
        compat(json!([["title", "in", ["a", null]]])).await.0,
        "IFNULL(`title`, ?) IN (?, ?) OR IFNULL(`title`, ?) IS NULL"
    );
    assert_eq!(
        compat(json!([["status", "in", null]])).await.0,
        "IFNULL(`status`, ?) IN (?) OR IFNULL(`status`, ?) IS NULL"
    );
    // Mode qb tanpa IFNULL; `in None` menjadi IS NULL.
    assert_eq!(qb(json!([["title", "!=", "x"]])).await.0, "`title` <> ?");
    assert_eq!(
        qb(json!([["status", "in", null]])).await.0,
        "`status` IS NULL"
    );
    assert_eq!(
        qb(json!([["title", "not in", ["x", null]]])).await,
        ("`title` NOT IN (?, ?)".into(), vec![s("x"), V::Null])
    );
    // Aritmetika dan regex juga dibungkus IFNULL di compat.
    assert_eq!(
        compat(json!([["title", "*", "x"]])).await.0,
        "IFNULL(`title`, ?)*?"
    );
    assert_eq!(
        compat(json!([["title", "regex", "^A"]])).await.0,
        "IFNULL(`title`, ?) REGEX ?"
    );
}

#[tokio::test]
async fn in_not_in_dan_tuple_kosong() {
    assert_eq!(
        qb(json!([["name", "in", "a,b"]])).await,
        ("`name` IN (?, ?)".into(), vec![s("a"), s("b")])
    );
    assert_eq!(
        qb(json!([["qty", "in", []]])).await.0,
        "`qty` IN (?) OR `qty` IS NULL"
    );
    assert_eq!(
        qb(json!([["qty", "in", [true, null, 2.5]]])).await,
        (
            "`qty` IN (?, ?, ?) OR `qty` IS NULL".into(),
            vec![V::Int(1), s(""), V::Float(2.5)]
        )
    );
    assert_eq!(
        qb(json!([["title", "in", {"a": 1, "b": 2}]])).await.1,
        vec![s("{\n \"a\": 1"), s("\n \"b\": 2\n}")]
    );
    assert_eq!(
        qb(json!([["qty", "not in", []]])).await.0,
        "`qty` NOT IN (?)"
    );
    // Tuple `("",)` dari list kosong pada operator skalar setara `''`.
    assert_eq!(
        qb(json!([["qty", ">", []]])).await,
        ("`qty` > ?".into(), vec![s("")])
    );
    let e = err(json!([["qty", "in", 5]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::TypeError, "'int' object is not iterable")
    );
    let e = err(json!([["qty", "in", 1.5]])).await;
    assert_eq!(e.message, "'float' object is not iterable");
    let e = err(json!([["qty", "not in", true]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::AttributeError,
            "'int' object has no attribute 'nodes_'"
        )
    );
}

#[tokio::test]
async fn nilai_list_menjadi_sql_tidak_sah() {
    assert_eq!(qb(json!([["qty", "=", [1, 2]]])).await.0, "`qty` = [?,?]");
    assert_eq!(
        qb(json!([["title", "like", ["a"]]])).await.0,
        "`title` LIKE [?]"
    );
    assert_eq!(qb(json!([["qty", "+", [1]]])).await.0, "`qty` + [?]");
    assert_eq!(
        qb(json!([["qty", "in", [[1, 2], 3]]])).await.0,
        "`qty` IN ([?,?],?)"
    );
    assert_eq!(
        qb(json!([["qty", "between", [[1], 2]]])).await.0,
        "`qty` BETWEEN [?] AND ?"
    );
    assert_eq!(qb(json!([["qty", "=", [[]]]])).await.0, "`qty` = [[]]");
    assert_eq!(
        qb(json!([["title", "ilike", "a%"]])).await.0,
        "`title` ILIKE ?"
    );
}

#[tokio::test]
async fn aritmetika_sebagai_kondisi() {
    assert_eq!(
        qb(json!([["qty", "+", 1]])).await,
        ("`qty`+?".into(), vec![V::Int(1)])
    );
    // sea-query mengurung ekspresi kustom di dalam AND; semantik sama dengan `qty-1 AND qty/2` pypika.
    assert_eq!(
        qb(json!([["qty", "-", 1], ["qty", "/", 2]])).await.0,
        "(`qty`-?) AND (`qty`/?)"
    );
}

#[tokio::test]
async fn is_dan_nilai_kosong_per_fieldtype() {
    assert_eq!(
        qb(json!([["user", "is", "set"]])).await,
        ("`user` <> ?".into(), vec![s("")])
    );
    assert_eq!(
        qb(json!([["posting_date", "is", "not set"]])).await.0,
        "`posting_date` IS NULL"
    );
    assert_eq!(
        qb(json!([["qty", "is", "Not Set"]])).await,
        ("`qty` IS NULL OR `qty` = ?".into(), vec![V::Int(0)])
    );
    assert_eq!(
        qb(json!([["start_time", "is", "set"]])).await.1,
        vec![s("00:00:00")]
    );
    assert_eq!(
        qb(json!([["duration", "IS", "set"]])).await.1,
        vec![V::Int(0)]
    );
    assert_eq!(
        qb(json!([["creation", "is", "set"]])).await.0,
        "`creation` IS NOT NULL"
    );
    assert_eq!(
        qb(json!([["docstatus", "is", "set"]])).await.1,
        vec![V::Int(0)]
    );
    // Field link: nilai kosong dari meta DocType tabel join (User).
    assert_eq!(
        qb(json!([
            ["user.creation", "is", "not set"],
            ["user.enabled", "is", "set"]
        ]))
        .await,
        (
            "`tab_User_1`.`creation` IS NULL AND `tab_User_1`.`enabled` <> ?".into(),
            vec![V::Int(0)]
        )
    );
    // `is` tidak kena IFNULL compat.
    assert_eq!(
        compat(json!([["title", "is", "set"]])).await.0,
        "`title` <> ?"
    );
    for v in [json!("x"), json!(null), json!(true), json!(["set"])] {
        let e = err(json!([["title", "is", v]])).await;
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::ValueError,
                "`is` operator only supports `set` and `not set` as value"
            )
        );
    }
}

#[tokio::test]
async fn between_slice_dan_tanggal() {
    assert_eq!(
        qb(json!([["qty", "between", [1]]])).await,
        ("`qty` BETWEEN ? AND ?".into(), vec![V::Null, V::Int(1)])
    );
    assert_eq!(
        qb(json!([["qty", "between", [1, 2, 3]]])).await.1,
        vec![V::Int(1), V::Int(2)]
    );
    assert_eq!(
        qb(json!([["qty", "between", []]])).await.1,
        vec![V::Null, s("")]
    );
    assert_eq!(
        qb(json!([["qty", "between", null]])).await.0,
        "`qty` IS NULL"
    );
    let e = err(json!([["qty", "between", [1, 2, 3, 4]]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::TypeError,
            "slice expected at most 3 arguments, got 4"
        )
    );
    let e = err(json!([["qty", "between", 5]])).await;
    assert_eq!(
        e.message,
        "slice() argument after * must be an iterable, not int"
    );
    // Teks: hari ini (TestEnv 7 Des 2026); Datetime/`creation`/field tidak dikenal -> awal dan akhir hari.
    assert_eq!(
        qb(json!([["creation", "between", "x"], ["qty", "between", {"a": 1}]]))
            .await
            .1,
        vec![
            s("2026-12-07 00:00:00.000000"),
            s("2026-12-07 23:59:59.999999"),
            s("2026-12-07"),
            s("2026-12-07")
        ]
    );
    assert_eq!(
        qb(json!([[
            "creation",
            "between",
            ["2026-12-01", "2026-12-07 10:00"]
        ]]))
        .await
        .1,
        vec![
            s("2026-12-01 00:00:00.000000"),
            s("2026-12-07 10:00:00.000000")
        ]
    );
    assert_eq!(
        qb(json!([["posting_dt", "between", ["", "0001-01-01"]]]))
            .await
            .1,
        vec![s("2026-12-07 00:00:00.000000"), V::Null]
    );
    assert_eq!(
        qb(json!([[
            "posting_date",
            "between",
            ["2026-12-01 10:00:00", "x"]
        ]]))
        .await
        .1,
        vec![s("2026-12-01 10:00:00"), s("x")]
    );
    // Backtick: nama field `` `creation` `` tidak dikenali, tanpa perluasan.
    assert_eq!(
        qb(json!([[
            "`tabKT Simple`.`creation`",
            "between",
            ["2026-12-01", "2026-12-01"]
        ]]))
        .await
        .1,
        vec![s("2026-12-01"), s("2026-12-01")]
    );
    // Link: nama setelah titik (`creation`) diperluas.
    assert_eq!(
        where_of(
            "KT Parent",
            QueryMode::Qb,
            json!([["simple.creation", "between", ["2026-12-01", "2026-12-02"]]])
        )
        .await,
        (
            "`tab_KT Simple_1`.`creation` BETWEEN ? AND ?".into(),
            vec![
                s("2026-12-01 00:00:00.000000"),
                s("2026-12-02 23:59:59.999999")
            ]
        )
    );
    // Format non-ISO lewat `dateutil` (dulu D-4 S-QUERY-05): `Dec 7 2026` berspasi -> `get_datetime` (jam tidak
    // diperluas ke akhir hari), `2026-12-07` -> `getdate` + akhir hari.
    assert_eq!(
        qb(json!([[
            "creation",
            "between",
            ["Dec 7 2026", "2026-12-07"]
        ]]))
        .await
        .1,
        vec![
            s("2026-12-07 00:00:00.000000"),
            s("2026-12-07 23:59:59.999999")
        ]
    );
}

#[tokio::test]
async fn timespan_previous_next() {
    assert_eq!(
        qb(json!([["creation", "timespan", "today"]])).await.1,
        vec![
            s("2026-12-07 00:00:00.000000"),
            s("2026-12-07 23:59:59.999999")
        ]
    );
    assert_eq!(
        qb(json!([["posting_date", "Timespan", "last week"]])).await,
        (
            "`posting_date` BETWEEN ? AND ?".into(),
            vec![s("2026-11-29"), s("2026-12-05")]
        )
    );
    assert_eq!(
        qb(json!([["creation", "timespan", "Today"]])).await.0,
        "`creation` IS NULL"
    );
    assert_eq!(
        qb(json!([["creation", "previous", "1 week"]])).await.1,
        vec![
            s("2026-11-29 00:00:00.000000"),
            s("2026-12-05 23:59:59.999999")
        ]
    );
    // compat: `qty` NOT NULL tanpa IFNULL; `title` nullable dengan IFNULL.
    assert_eq!(
        compat(json!([["qty", "timespan", "today"]])).await.0,
        "`qty` BETWEEN ? AND ?"
    );
    assert_eq!(
        compat(json!([["title", "timespan", "today"]])).await.0,
        "IFNULL(`title`, ?) BETWEEN ? AND ?"
    );
    let e = err(json!([["creation", "previous", "2 weeks"]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::KeyError, "'2 weeks'")
    );
    let e = err(json!([["creation", "next", ["1 week"]]])).await;
    assert_eq!(
        e.message,
        "cannot use 'list' as a dict key (unhashable type: 'list')"
    );
    let e = err(json!([["creation", "next", {"a": 1}]])).await;
    assert_eq!(e.message, "'{\\n \"a\": 1\\n}'");
}

#[tokio::test]
async fn assign_dan_liked_by() {
    assert_eq!(
        qb(json!([["_assign", "=", "a_b%c!"]])).await,
        (
            "`_assign` LIKE ? ESCAPE '!'".into(),
            vec![s("%\"a!_b!%c!!\"%")]
        )
    );
    assert_eq!(
        qb(json!([["_assign", "in", "a,,b"]])).await.0,
        "`_assign` LIKE ? ESCAPE '!' OR `_assign` LIKE ? ESCAPE '!' OR (`_assign` IN (?) OR `_assign` IS NULL)"
    );
    assert_eq!(
        qb(json!([["_liked_by", "=", 5]])).await.0,
        "`_liked_by` LIKE ?"
    );
    assert_eq!(
        compat(json!([["_assign", "=", ""]])).await,
        ("`_assign` LIKE ?".into(), vec![s("")])
    );
    assert_eq!(
        compat(json!([["_assign", "not in", [null, "a"]]])).await.0,
        "IFNULL(`_assign`, ?) NOT LIKE ? ESCAPE '!' AND IFNULL(`_assign`, ?) NOT IN (?)"
    );
    // Backtick `_assign` bukan nama `_assign`: `=` biasa.
    assert_eq!(
        qb(json!([["`tabKT Simple`.`_assign`", "=", "a"]])).await.0,
        "`_assign` = ?"
    );
}

#[tokio::test]
async fn operator_dan_field_salah() {
    let e = err(json!([["qty", "~", 1]])).await;
    assert_eq!((e.exc, e.message.as_str()), (ExcType::KeyError, "'~'"));
    let e = err(json!({"qty": [5, 1]})).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::AttributeError,
            "'int' object has no attribute 'lower'"
        )
    );
    let e = err(json!([["qty", null, 1]])).await;
    assert_eq!(e.message, "'NoneType' object has no attribute 'lower'");
    let e = err(json!([[5, "=", 1]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::TypeError,
            "argument of type 'int' is not a container or iterable"
        )
    );
    let e = err(json!([[["qty"], "=", 1]])).await;
    assert_eq!(
        e.message,
        "expected string or bytes-like object, got 'list'"
    );
    let e = err(json!([[{"a": 1}, "=", 1]])).await;
    assert_eq!(
        e.message,
        "expected string or bytes-like object, got 'dict'"
    );
    // DocType bukan str dengan permission: `frappe.get_meta(5)` lebih dulu (tanpa permission: TypeError, uji
    // `doctype_filter_bukan_str`).
    let e = err(json!([[5, "qty", "=", 1]])).await;
    assert_eq!(e.message, "DocType 5 not found");
    let e = err(json!({"ti tle": 1})).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::ValidationError,
            "Invalid characters in fieldname: ti tle. Only letters, numbers, and underscores are allowed."
        )
    );
    let e = err(json!([["`qty`", "=", 1]])).await;
    assert_eq!(
        e.message,
        "Filter fields have invalid backtick notation: `qty`"
    );
    for f in ["user.full_name.x", "tabKT Simple.qty", "title.x"] {
        let e = err(json!([[f, "=", 1]])).await;
        assert_eq!(
            e.message,
            format!(
                "Invalid filter field format: {f}. Use 'fieldname' or 'link_fieldname.target_fieldname'."
            )
        );
    }
    let e = err(json!({"qty": ["=", 1, 2]})).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::ValueError,
            "too many values to unpack (expected 2, got 3)"
        )
    );
    let e = err(json!({"qty": []})).await;
    assert_eq!(e.message, "not enough values to unpack (expected 2, got 0)");
    let e = err(json!([["qty"]])).await;
    assert_eq!(e.message, "Unknown filter format: ['qty']");
    let e = err(json!([["qty", "=", 1], 5])).await;
    assert_eq!(
        e.message,
        "Invalid item type in filter list: int. Expected list, tuple, dict, or Criterion."
    );
    let e = err(json!(1.5)).await;
    assert_eq!(e.message, "Unsupported filters type: float");
    // Field tak dikenal ditolak permission (filterable) sebelum nilai.
    let e = err(json!([["nope", "in", 5]])).await;
    assert_eq!(e.exc, ExcType::PermissionError);
}

#[tokio::test]
async fn bersarang_kiri_ke_kanan() {
    assert_eq!(
        qb(json!([["qty", "=", 1], "or", ["qty", "=", 2]])).await.0,
        "`qty` = ? OR `qty` = ?"
    );
    assert_eq!(
        qb(json!([
            ["qty", "=", 1],
            "and",
            ["qty", "=", 2],
            "or",
            ["qty", "=", 3]
        ]))
        .await
        .0,
        "(`qty` = ? AND `qty` = ?) OR `qty` = ?"
    );
    assert_eq!(
        qb(json!([[["qty", "=", 1], "OR", ["qty", "=", 2]]]))
            .await
            .0,
        "`qty` = ? OR `qty` = ?"
    );
    assert_eq!(
        qb(json!([
            ["title", "=", "x"],
            "or",
            [["qty", "=", 1], "and", ["status", "=", "Open"]]
        ]))
        .await
        .0,
        "`title` = ? OR (`qty` = ? AND `status` = ?)"
    );
    assert_eq!(
        qb(json!([["KT Simple", "qty", "=", 1], "or", ["qty", 2]]))
            .await
            .0,
        "`qty` = ? OR `qty` = ?"
    );
    // or_filters bersarang menjadi satu kriteria AND (sea-query meratakan AND bertingkat; pypika menulis
    // `title='x' AND (qty=1 AND status='Open')`, semantik sama).
    let mut env = TestEnv::new(metas());
    let (sql, _) = query(
        &mut env,
        "KT Simple",
        QueryMode::Qb,
        json!({"title": "x"}),
        json!([["qty", "=", 1], "and", ["status", "=", "Open"]]),
    )
    .await
    .unwrap();
    assert!(
        sql.ends_with("WHERE `title` = ? AND `qty` = ? AND `status` = ?"),
        "{sql}"
    );
    // or_filters bersarang `or` tetap satu kriteria berkurung di dalam AND.
    let mut env = TestEnv::new(metas());
    let (sql, _) = query(
        &mut env,
        "KT Simple",
        QueryMode::Qb,
        json!({"title": "x"}),
        json!([["qty", "=", 1], "or", ["status", "=", "Open"]]),
    )
    .await
    .unwrap();
    assert!(
        sql.ends_with("WHERE `title` = ? AND (`qty` = ? OR `status` = ?)"),
        "{sql}"
    );
}

#[tokio::test]
async fn bersarang_error_dua_pesan() {
    let cases = [
        (
            json!(["or", ["qty", "=", 1]]),
            "Invalid start for filter condition: or. Expected a list or tuple.",
        ),
        (
            json!([["qty", "=", 1], "xor", ["qty", "=", 2]]),
            "Expected 'and' or 'or' operator, found: xor",
        ),
        (
            json!([["qty", "=", 1], "or"]),
            "Filter condition missing after operator: or",
        ),
        (
            json!([["qty", "=", 1], "or", {"qty": 2}]),
            "Invalid filter condition: {'qty': 2}. Expected a list or tuple.",
        ),
        (
            json!([["qty", "=", 1, 2, 3, 4], "or", ["qty", "=", 2]]),
            "Invalid simple filter format: ['qty', '=', 1, 2, 3, 4]",
        ),
        (
            json!([["creation", "previous", "x"], "or", ["qty", "=", 2]]),
            "Invalid simple filter format: ['creation', 'previous', 'x']",
        ),
    ];
    for (filters, first) in cases {
        let mut env = TestEnv::new(metas());
        let e = match query(
            &mut env,
            "KT Simple",
            QueryMode::Qb,
            filters.clone(),
            Json::Null,
        )
        .await
        {
            Err(e) => FrappeError::from(e),
            Ok(_) => panic!("tidak error: {filters}"),
        };
        let wrapped = format!(
            "Error parsing nested filters: {}. {first}",
            super::super::py::repr(&filters)
        );
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::ValidationError, wrapped.as_str())
        );
        let logged: Vec<Json> = env.messages.iter().map(|m| m.message.clone()).collect();
        assert_eq!(logged, vec![json!(first)], "{filters}");
        assert_eq!(e.pending_message.map(|m| m.message), Some(json!(wrapped)));
    }
    // Error Python dibungkus dengan kelas asli dan satu pesan saja.
    let mut env = TestEnv::new(metas());
    let filters = json!([["qty", "in", 5], "or", ["qty", "=", 2]]);
    let e = FrappeError::from(
        query(&mut env, "KT Simple", QueryMode::Qb, filters, Json::Null)
            .await
            .unwrap_err(),
    );
    assert_eq!(e.exc, ExcType::TypeError);
    assert_eq!(
        e.message,
        "Error parsing nested filters: [['qty', 'in', 5], 'or', ['qty', '=', 2]]. 'int' object is not iterable"
    );
    assert!(env.messages.is_empty());
    // repr Python di pesan.
    let e = err(json!([
        ["title", "=", "it's"],
        "xor",
        ["qty", "=", 1.0],
        "or",
        [null, true]
    ]))
    .await;
    assert_eq!(
        e.message,
        "Error parsing nested filters: [['title', '=', \"it's\"], 'xor', ['qty', '=', 1.0], 'or', [None, True]]. \
         Expected 'and' or 'or' operator, found: xor"
    );
    let e = err(json!([5, "or", ["qty", "=", 2]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::ValueError,
            "Invalid item type in filter list: int. Expected list, tuple, dict, or Criterion."
        )
    );
}

#[tokio::test]
async fn join_link_dan_child() {
    assert_eq!(
        where_of(
            "KT Simple",
            QueryMode::Compat,
            json!([["user.full_name", "!=", "x"]])
        )
        .await,
        (
            "IFNULL(`tab_User_1`.`full_name`, ?) <> ?".into(),
            vec![s(""), s("x")]
        )
    );
    let mut env = TestEnv::new(metas());
    let (sql, _) = query(
        &mut env,
        "KT Parent",
        QueryMode::Qb,
        json!([
            ["simple.title", "=", "a"],
            ["items.item", "=", "x"],
            ["simple.qty", ">", 1]
        ]),
        Json::Null,
    )
    .await
    .unwrap();
    assert_eq!(
        sql,
        "SELECT `tabKT Parent`.`name` FROM `tabKT Parent` \
         LEFT JOIN `tabKT Simple` AS `tab_KT Simple_1` ON `tab_KT Simple_1`.`name` = `tabKT Parent`.`simple` \
         LEFT JOIN `tabKT Child` ON `tabKT Child`.`parent` = `tabKT Parent`.`name` AND `tabKT Child`.`parenttype` = ? \
         AND `tabKT Child`.`parentfield` = ? \
         WHERE `tab_KT Simple_1`.`title` = ? AND `tabKT Child`.`item` = ? AND `tab_KT Simple_1`.`qty` > ?"
    );
    // `[child, f, op, v]`, field child otomatis, dan join pertama yang menang.
    for f in [
        json!([["KT Child", "item", "=", "x"]]),
        json!({"item": "x"}),
        json!([["KT Child", "item", "=", "x"], ["items.qty", ">", 1]]),
    ] {
        let (w, _) = where_of("KT Parent", QueryMode::Qb, f).await;
        assert!(w.starts_with("`tabKT Child`.`item` = ?"), "{w}");
    }
    // DocType lain bukan child: kolom tanpa join; namespace untuk semua kolom.
    let mut env = TestEnv::new(metas());
    let (sql, _) = query(
        &mut env,
        "KT Parent",
        QueryMode::Qb,
        json!([["KT Simple", "title", "=", "x"]]),
        Json::Null,
    )
    .await
    .unwrap();
    assert_eq!(
        sql,
        "SELECT `tabKT Parent`.`name` FROM `tabKT Parent` WHERE `tabKT Simple`.`title` = ?"
    );
    // CORE_DOCTYPES: tanpa pencarian child (`frappe.qb.get_query`, tanpa permission; dengan permission field
    // yang tidak ada ditolak `check_filter_field_permission` lebih dulu).
    let mut env = TestEnv::new(metas()).ignore();
    let fields = json!(["name"]);
    let filters = json!({"fieldname": "title"});
    let mut q = GetQuery::new("DocType", &fields);
    q.access = Access::Ignore;
    q.mode = QueryMode::Qb;
    q.order_by = Some(&Json::Null);
    q.filters = Some(&filters);
    let (sql, _) = get_query(&q, &mut env).await.unwrap().build().unwrap();
    assert_eq!(sql, "SELECT `name` FROM `tabDocType` WHERE `fieldname` = ?");
    assert_eq!(
        err_on("DocType", json!({"fieldname": "title"})).await.exc,
        ExcType::PermissionError
    );
    // Backtick tabel lain: kolom DocType itu.
    assert_eq!(
        where_of(
            "KT Simple",
            QueryMode::Qb,
            json!([["`tabUser`.`name`", "=", "x"]])
        )
        .await
        .0,
        "`tabUser`.`name` = ?"
    );
}

/// `get_query` tanpa permission (`frappe.qb.get_query`, mode qb).
async fn query_ignore(doctype: &str, filters: Json) -> Result<(String, Vec<V>), QueryError> {
    let mut env = TestEnv::new(metas()).ignore();
    let fields = json!(["name"]);
    let mut q = GetQuery::new(doctype, &fields);
    q.access = Access::Ignore;
    q.mode = QueryMode::Qb;
    q.order_by = Some(&Json::Null);
    q.filters = Some(&filters);
    Ok(get_query(&q, &mut env).await?.build()?)
}

#[tokio::test]
async fn validasi_nama_doctype_seperti_qb_doctype() {
    // `frappe.qb.DocType` (`TABLE_NAME_PATTERN`) setelah cek permission field (field opsional dilewati), oracle:
    // `[["KT.Simple", "_assign", "=", "x"]]` -> ValidationError "Invalid DocType: KT.Simple".
    for (doctype, field) in [("KT Parent", "_assign"), ("KT Parent", "name")] {
        let filters = json!([["KT.Simple", field, "=", "x"]]);
        let e = FrappeError::from(query_ignore(doctype, filters).await.unwrap_err());
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::ValidationError, "Invalid DocType: KT.Simple")
        );
    }
    let e = err(json!([["KT.Simple", "_assign", "=", "x"]])).await;
    assert_eq!(e.message, "Invalid DocType: KT.Simple");
    // Dengan permission field bukan opsional: meta DocType itu dimuat lebih dulu (tidak ada -> 404).
    let e = err(json!([["KT.Simple", "name", "=", "x"]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::DoesNotExistError, "DocType KT.Simple not found")
    );
    let e = FrappeError::from(
        query_ignore("KT Simple", json!([["`tabKT\tSimple`.`name`", "=", "x"]]))
            .await
            .unwrap_err(),
    );
    assert_eq!(e.message, "Invalid DocType: KT\tSimple");
    // Nama berakhiran `\n` lolos `re.match(...$)`.
    assert!(super::validate_doctype("KT Simple\n").is_ok());
    assert!(super::validate_doctype("Küche").is_err());
}

#[tokio::test]
async fn doctype_filter_bukan_str() {
    // Dengan permission: `frappe.get_meta(x)` (oracle: "DocType 5 not found", "DocType True not found").
    for (v, msg) in [
        (json!(5), "DocType 5 not found"),
        (json!(true), "DocType True not found"),
    ] {
        let e = err(json!([[v, "name", "=", "x"]])).await;
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::DoesNotExistError, msg)
        );
        assert_eq!(e.doctype.as_deref(), Some("DocType"));
    }
    let e = err(json!([[["a"], "name", "=", "x"]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::TypeError,
            "cannot use 'list' as a set element (unhashable type: 'list')"
        )
    );
    // Pesan `frappe.throw` `Document.load_from_db` tetap di `message_log`; TypeError tanpa exc id.
    assert!(e.exc_id.is_none());
    assert_eq!(
        e.pending_message.map(|m| m.message),
        Some(json!("DocType ['a'] not found"))
    );
    let mut env = TestEnv::new(metas());
    assert!(matches!(
        query(
            &mut env,
            "KT Simple",
            QueryMode::Qb,
            json!([[{"a": 1}, "name", "=", "x"]]),
            Json::Null
        )
        .await,
        Err(QueryError::Unsupported(_))
    ));
    // Field opsional (permission dilewati) atau tanpa permission: `frappe.qb.DocType(1.5)`.
    let e = err(json!([[1.5, "_assign", "=", "x"]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::TypeError,
            "expected string or bytes-like object, got 'float'"
        )
    );
    let e = FrappeError::from(
        query_ignore("KT Simple", json!([[5, "name", "=", "x"]]))
            .await
            .unwrap_err(),
    );
    assert_eq!(e.message, "expected string or bytes-like object, got 'int'");
}

#[tokio::test]
async fn nested_set_field_tanpa_options_dan_grup_tunggal() {
    // `_df.options` NULL (field Data) -> `frappe.qb.DocType(None)` (oracle: TypeError NoneType).
    let e = err(json!([["title", "descendants of", "x"]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::TypeError,
            "expected string or bytes-like object, got 'NoneType'"
        )
    );
    // Grup tunggal: `_condition_to_criterion(inner)`; operator logika di posisi operator filter sederhana.
    let filters = json!([["qty", "and", 1]]);
    let e = err(filters).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::ValidationError,
            "Error parsing nested filters: [['qty', 'and', 1]]. Invalid simple filter format: ['qty', 'and', 1]"
        )
    );
}

#[tokio::test]
async fn doctype_tidak_ada_di_konversi_tanggal() {
    // `frappe.get_meta(doctype)` tanpa `try` pada konversi between: DocType tidak ada -> 404.
    let e = err_on(
        "KT Parent",
        json!([["Nope", "creation", "between", ["2026-12-01", "2026-12-02"]]]),
    )
    .await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (ExcType::DoesNotExistError, "DocType Nope not found")
    );
}

#[tokio::test]
async fn permission_field_filter_join() {
    // Administrator (TestEnv): field child dan link dicek pada DocType masing-masing.
    let e = err_on("KT Parent", json!([["simple.nope", "=", 1]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::PermissionError,
            "You do not have permission to access field: <strong>KT Simple.nope</strong>"
        )
    );
    let e = err_on("KT Parent", json!([["items", "=", 1]])).await;
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::ValidationError,
            "<strong>KT Parent.items</strong> is a table field. Use one of its fields instead, for example <strong>items.name</strong>."
        )
    );
    // Tanpa permission (`frappe.get_all`): tidak dicek; kolom ditolak allowlist saat dijalankan.
    let mut env = TestEnv::new(metas()).ignore();
    let fields = json!(["name"]);
    let filters = json!([["simple.nope", "=", 1]]);
    let mut q = GetQuery::new("KT Parent", &fields);
    q.access = Access::Ignore;
    q.filters = Some(&filters);
    let built = get_query(&q, &mut env).await.unwrap();
    let e = FrappeError::from(built.check_columns().unwrap_err());
    assert_eq!(
        e.exception_line(),
        "MySQLdb.OperationalError: (1054, \"Unknown column 'tab_KT Simple_1.nope' in 'WHERE'\")"
    );
}
