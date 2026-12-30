//! Golden corpus of `format_value` and the Version `get_diff` (FR-DOC-9, M3 S11, gaps G6) against the oracle's output
//! (Python 3.14, frappe v16.63.1, babel 2.18): `utils/formatters.py:format_value` for all fieldtypes that a Version
//! diff can reach in 60 settings profiles, and `core/doctype/version/version.py:get_diff` for in-memory documents
//! (scalars, child tables, `field_currency` cache, Link titles, amend).
//!
//! Regenerating the corpus (read-only, the transaction is rolled back; see the head of `data/format_gen.py`):
//!
//! ```text
//! B64=$(base64 -w0 crates/karat-doc/tests/data/format_gen.py)
//! docker compose -p karat-oracle exec -T backend bash -c \
//!   'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
//!   <<<"exec(__import__('base64').b64decode('$B64').decode())" \
//!   | grep -o 'FG| .*' | sed 's/^FG| //' | tr -d '\n' > crates/karat-doc/tests/data/format.oracle.json
//! ```
//!
//! Cases answered with D-4 (`NotImplementedError`) may only come from the registered stub categories: a zone offset
//! with fractional seconds (S-DOC-22) and CLDR data other than `en` (S-MISC-05). Non-ISO date/time text is parsed by
//! `karat_core::dateutil` (formerly D-4 S-DOC-15, ported in M5 S23).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use indexmap::IndexMap;
use karat_core::{
    BoxFuture, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value,
};
use karat_doc::Metas;
use karat_doc::flags::DocFlags;
use karat_doc::format::{
    self, CurrencyRow, FieldCurrency, FormatEnv, FormatSettings, format_value, parse_iso_date,
};
use karat_doc::version::get_diff;
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::Arc;
use time::{PrimitiveDateTime, Time};

/// Valid D-4 message prefixes (STUB S-DOC-22 and S-MISC-05).
const D4_ALLOWED: [&str; 4] = [
    "get_datetime with a fractional-second offset",
    "Babel field",
    "Babel locale",
    "strftime directive",
];

/// Upper limit of D-4 cases: an increase means the port regressed.
const D4_MAX: usize = 10;

fn corpus() -> Vec<Json> {
    let raw = include_str!("data/format.oracle.json");
    let mut c: Json = serde_json::from_str(raw).unwrap();
    match c["cases"].take() {
        Json::Array(cases) => cases,
        _ => panic!("corpus without cases"),
    }
}

struct Data {
    site: Map<String, Json>,
    profiles: Map<String, Json>,
    currencies: Arc<Vec<CurrencyRow>>,
    metas: Arc<HashMap<String, Arc<DocMeta>>>,
    titled: Arc<Vec<(String, Json)>>,
    languages: Vec<(String, bool)>,
}

fn data(cases: &[Json]) -> Data {
    let d = cases.iter().find(|c| c["kind"] == "data").unwrap();
    let text = |v: &Json| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let currencies = d["currencies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| CurrencyRow {
            name: c["name"].as_str().unwrap().to_owned(),
            symbol: text(&c["symbol"]),
            symbol_on_right: c["symbol_on_right"].as_i64().unwrap_or(0) != 0,
            fraction_units: c["fraction_units"].as_i64().filter(|n| *n != 0),
            number_format: text(&c["number_format"]),
        })
        .collect();
    let mut metas = HashMap::new();
    for m in d["metas"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        let mut meta = DocMeta::new(name);
        meta.attrs.insert("name".into(), Value::from(name));
        for (k, v) in m["attrs"].as_object().unwrap() {
            meta.attrs.insert(k.clone(), karat_doc::pyval::from_json(v));
        }
        meta.fields = m["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                let values: IndexMap<String, Value> = f
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (k.clone(), karat_doc::pyval::from_json(v)))
                    .collect();
                MetaRow::new("DocField", values)
            })
            .collect();
        metas.insert(name.to_owned(), Arc::new(meta));
    }
    let titled = d["titled"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["name"].as_str().unwrap().to_owned(), t["title"].clone()))
        .collect();
    let languages = d["languages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l[0].as_str().unwrap().to_owned(), l[1].as_bool().unwrap()))
        .collect();
    assert_eq!(
        d["today_is_utc"], true,
        "the corpus must be generated with a UTC clock"
    );
    Data {
        site: d["site"].as_object().unwrap().clone(),
        profiles: d["profiles"].as_object().unwrap().clone(),
        currencies: Arc::new(currencies),
        metas: Arc::new(metas),
        titled: Arc::new(titled),
        languages,
    }
}

/// Profile settings: `SITE` overwritten by `PROFILES[profile]` (like `apply()` in the generator).
fn settings(data: &Data, profile: &str, now: PrimitiveDateTime) -> FormatSettings {
    let mut cur = data.site.clone();
    for (k, v) in data.profiles[profile].as_object().unwrap() {
        cur.insert(k.clone(), v.clone());
    }
    let s = |k: &str| cur[k].as_str().map(str::to_owned);
    let cint = |k: &str| match &cur[k] {
        Json::String(x) => x.trim().parse::<i64>().unwrap_or(0),
        Json::Number(n) => n.as_i64().unwrap_or(0),
        _ => 0,
    };
    FormatSettings {
        lang: s("lang").unwrap(),
        number_format: s("number_format").unwrap(),
        date_format: s("date_format").unwrap(),
        time_format: s("time_format").unwrap(),
        currency_precision: match &cur["currency_precision"] {
            Json::Null => None,
            Json::String(x) if x.is_empty() => None,
            _ => Some(cint("currency_precision")),
        },
        float_precision: match cint("float_precision") {
            0 => 3,
            n => n,
        },
        use_number_format_from_currency: cint("use_number_format_from_currency") != 0,
        hide_currency_symbol: matches!(s("hide_currency_symbol").as_deref(), Some("1" | "Yes")),
        default_currency: s("currency").filter(|c| !c.is_empty()),
        rounding_method: s("rounding_method"),
        now_utc: now,
    }
}

/// [`FormatEnv`] from the corpus data (`tabCurrency`, meta, `tabKT Titled` of the oracle).
struct CorpusEnv {
    settings: FormatSettings,
    currencies: Arc<Vec<CurrencyRow>>,
    metas: Arc<HashMap<String, Arc<DocMeta>>>,
    titled: Arc<Vec<(String, Json)>>,
    field_currency: FieldCurrency,
}

impl CorpusEnv {
    fn new(data: &Data, settings: FormatSettings) -> Self {
        Self {
            settings,
            currencies: data.currencies.clone(),
            metas: data.metas.clone(),
            titled: data.titled.clone(),
            field_currency: FieldCurrency::default(),
        }
    }
}

impl FormatEnv for CorpusEnv {
    fn settings(&self) -> &FormatSettings {
        &self.settings
    }

    fn field_currency(&mut self) -> &mut FieldCurrency {
        &mut self.field_currency
    }

    fn currency<'a>(
        &'a mut self,
        name: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<CurrencyRow>>> {
        // MariaDB `WHERE name = %s` (collation `utf8mb4_unicode_ci`): case-insensitive.
        Box::pin(async move {
            Ok(self
                .currencies
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))
                .cloned())
        })
    }

    fn meta<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, FrappeResult<Arc<DocMeta>>> {
        Box::pin(async move {
            Ok(match self.metas.get(doctype) {
                Some(m) => m.clone(),
                // Link target outside the dump (User): on the oracle `show_title_field_in_link = 0`.
                None => Arc::new(DocMeta::new(doctype)),
            })
        })
    }

    fn cached_value<'a>(
        &'a mut self,
        doctype: &'a str,
        _name: &'a Value,
        _fieldname: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Value>> {
        Box::pin(async move {
            Err(FrappeError::internal(format!(
                "the corpus does not contain get_cached_value {doctype}"
            )))
        })
    }

    fn name_and_field<'a>(
        &'a mut self,
        doctype: &'a str,
        field: &'a str,
        names: &'a [Value],
    ) -> BoxFuture<'a, FrappeResult<Vec<(Value, Value)>>> {
        Box::pin(async move {
            assert_eq!((doctype, field), ("KT Titled", "title"));
            Ok(self
                .titled
                .iter()
                .filter(|(n, _)| {
                    names.iter().any(|v| {
                        karat_doc::pyval::as_str(v).is_some_and(|s| s.eq_ignore_ascii_case(n))
                    })
                })
                .map(|(n, t)| (Value::from(n.as_str()), karat_doc::pyval::from_json(t)))
                .collect())
        })
    }
}

fn parse_datetime(s: &str) -> PrimitiveDateTime {
    let (d, t) = s.split_once(' ').unwrap();
    let date = parse_iso_date(d).unwrap();
    let (hms, frac) = t.split_once('.').unwrap_or((t, "0"));
    let p: Vec<u8> = hms.split(':').map(|x| x.parse().unwrap()).collect();
    let micro: u32 = format!("{frac:0<6}")[..6].parse().unwrap();
    PrimitiveDateTime::new(date, Time::from_hms_micro(p[0], p[1], p[2], micro).unwrap())
}

/// Encoded Python value -> [`Value`]; None for shapes without an equivalent (`$repr`, `$time`, aware).
fn decode(v: &Json) -> Option<Value> {
    let Json::Object(m) = v else {
        return Some(karat_doc::pyval::from_json(v));
    };
    if m.contains_key("offset") {
        return None;
    }
    if let Some(d) = m.get("$date") {
        return Some(Value::Date(parse_iso_date(d.as_str()?)?));
    }
    if let Some(d) = m.get("$datetime") {
        return Some(Value::Datetime(parse_datetime(d.as_str()?)));
    }
    if let Some(us) = m.get("$timedelta") {
        return Some(Value::Time(time::Duration::microseconds(us.as_i64()?)));
    }
    if let Some(j) = m.get("$json") {
        return Some(Value::Json(j.clone()));
    }
    None
}

/// [`Value`] -> Python encoding of the corpus (the inverse of `decode`).
fn encode(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Int(i) => Json::from(*i),
        Value::Float(f) => Json::from(*f),
        Value::Str(s) => Json::String(s.clone()),
        Value::Date(d) => serde_json::json!({"$date": d.to_string()}),
        Value::Datetime(dt) => serde_json::json!({"$datetime": format!(
            "{} {:02}:{:02}:{:02}.{:06}",
            dt.date(),
            dt.hour(),
            dt.minute(),
            dt.second(),
            dt.microsecond()
        )}),
        Value::Time(td) => serde_json::json!({"$timedelta": td.whole_microseconds() as i64}),
        Value::Json(j @ (Json::Array(_) | Json::Object(_))) => serde_json::json!({"$json": j}),
        Value::Json(j) => j.clone(),
    }
}

fn decode_doc(dump: &Json, metas: &HashMap<String, Arc<DocMeta>>) -> Option<Document> {
    let obj = dump.as_object()?;
    let doctype = obj["doctype"].as_str()?;
    let meta = metas.get(doctype)?;
    let tables: Vec<&str> = meta
        .table_fields(true)
        .into_iter()
        .filter_map(MetaRow::fieldname)
        .collect();
    let mut doc = Document::new(doctype);
    for (k, v) in obj {
        if k == "doctype" {
            continue;
        }
        if tables.contains(&k.as_str()) {
            let rows = v
                .as_array()?
                .iter()
                .map(|r| decode_doc(r, metas))
                .collect::<Option<Vec<_>>>()?;
            doc.children.insert(k.clone(), rows);
        } else {
            doc.set(k.as_str(), decode(v)?);
        }
    }
    Some(doc)
}

/// `now` of the case: the naive UTC clock before/after the call (Date: date only).
fn now_candidates(case: &Json) -> Vec<PrimitiveDateTime> {
    let fixed = parse_datetime("2026-12-08 12:00:00");
    let Some(now) = case.get("now").and_then(Json::as_array) else {
        return vec![fixed];
    };
    now.iter()
        .map(|n| match decode(n) {
            Some(Value::Date(d)) => d.midnight(),
            Some(Value::Datetime(dt)) => dt,
            other => panic!("unknown now {other:?}"),
        })
        .collect()
}

/// Result of one case: passed, D-4 (message), or failed (description).
enum Verdict {
    Pass,
    D4(String),
    Fail(String),
}

fn judge(case: &Json, got: &FrappeResult<Json>) -> Verdict {
    match (got, case.get("out"), case.get("err")) {
        (Err(e), _, _) if e.exc == ExcType::NotImplementedError => Verdict::D4(e.message.clone()),
        (Ok(g), Some(want), None) if g == want => Verdict::Pass,
        (Err(e), None, Some(want))
            if want[0] == e.exc.name() && want[1].as_str() == Some(e.message.as_str()) =>
        {
            Verdict::Pass
        }
        (got, out, err) => Verdict::Fail(format!(
            "got {:?}, want out={out:?} err={err:?}",
            got.as_ref().map_err(|e| (e.exc.name(), e.message.clone()))
        )),
    }
}

#[tokio::test(flavor = "current_thread")]
async fn format_value_like_oracle() {
    let cases = corpus();
    let data = data(&cases);
    let (mut pass, mut skipped) = (0usize, 0usize);
    let mut d4: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        if case["kind"] != "format" {
            continue;
        }
        let Some(value) = decode(&case["v"]) else {
            skipped += 1;
            continue;
        };
        let mut df_values: IndexMap<String, Value> = IndexMap::new();
        df_values.insert(
            "fieldtype".into(),
            Value::from(case["ft"].as_str().unwrap()),
        );
        df_values.insert("fieldname".into(), Value::from("f"));
        if let Some(extra) = case.get("df").and_then(Json::as_object) {
            for (k, v) in extra {
                df_values.insert(k.clone(), karat_doc::pyval::from_json(v));
            }
        }
        let df = MetaRow::new("DocField", df_values);
        let doc = match case.get("doc") {
            Some(d) => match decode_doc(d, &data.metas) {
                Some(doc) => Some(doc),
                None => {
                    skipped += 1;
                    continue;
                }
            },
            None => None,
        };
        let currency = case.get("cur").and_then(Json::as_str);
        let profile = case["p"].as_str().unwrap();
        let mut verdict = Verdict::Fail("no clock candidate".into());
        for now in now_candidates(case) {
            let mut env = CorpusEnv::new(&data, settings(&data, profile, now));
            let got = format_value(&mut env, &value, &df, doc.as_ref(), currency)
                .await
                .map(|v| encode(&v));
            verdict = judge(case, &got);
            if matches!(verdict, Verdict::Pass) {
                break;
            }
        }
        match verdict {
            Verdict::Pass => pass += 1,
            Verdict::D4(msg) => d4.push(format!(
                "#{i} {profile} {} {}: {msg}",
                case["ft"], case["v"]
            )),
            Verdict::Fail(msg) => failures.push(format!(
                "#{i} {profile} {} v={} df={} doc?={} cur={currency:?}: {msg}",
                case["ft"],
                case["v"],
                case.get("df").unwrap_or(&Json::Null),
                case.get("doc").is_some()
            )),
        }
    }
    report("format_value", pass, skipped, &d4, &failures);
}

#[tokio::test(flavor = "current_thread")]
async fn get_diff_like_oracle() {
    let cases = corpus();
    let data = data(&cases);
    let (mut pass, skipped) = (0usize, 0usize);
    let mut d4: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for case in &cases {
        if case["kind"] != "diff" {
            continue;
        }
        let label = format!("{} [{}]", case["label"].as_str().unwrap(), case["p"]);
        let doctype = case["doctype"].as_str().unwrap();
        let meta = data.metas[doctype].clone();
        let mut metas = Metas::single((*meta).clone());
        for tf in meta.table_fields(true) {
            let child = tf.options().unwrap();
            metas.set_meta(data.metas[child].clone());
        }
        let old = decode_doc(&case["old"], &data.metas).unwrap();
        let new = decode_doc(&case["new"], &data.metas).unwrap();
        let mut flags = DocFlags::default();
        if let Some(f) = case.get("flags").and_then(Json::as_object) {
            let raw = |v: &Json| match v.get("$json") {
                Some(j) => j.clone(),
                None => v.clone(),
            };
            flags.via_data_import = f.get("via_data_import").map(raw);
            flags.updater_reference = f.get("updater_reference").map(raw);
        }
        let mut env = CorpusEnv::new(
            &data,
            settings(&data, case["p"].as_str().unwrap(), now_candidates(case)[0]),
        );
        let got = get_diff(&mut env, &old, &new, &metas, &flags)
            .await
            .map(|d| match d {
                None => Json::Null,
                Some(d) => Json::String(karat_core::json::as_json_compact(&Json::Object(d))),
            });
        match judge(case, &got) {
            Verdict::Pass => pass += 1,
            Verdict::D4(msg) => d4.push(format!("{label}: {msg}")),
            Verdict::Fail(msg) => failures.push(format!("{label}: {msg}")),
        }
    }
    assert!(pass >= 30, "diff cases passed {pass}");
    report("get_diff", pass, skipped, &d4, &failures);
}

fn report(what: &str, pass: usize, skipped: usize, d4: &[String], failures: &[String]) {
    eprintln!(
        "{what}: passed {pass}, D-4 {}, skipped {skipped}, failed {}",
        d4.len(),
        failures.len()
    );
    for line in d4 {
        eprintln!("  D-4 {line}");
    }
    let bad_d4: Vec<&String> = d4
        .iter()
        .filter(|l| !D4_ALLOWED.iter().any(|p| l.contains(p)))
        .collect();
    assert!(
        bad_d4.is_empty(),
        "D-4 outside the stub categories: {bad_d4:#?}"
    );
    assert!(d4.len() <= D4_MAX, "D-4 {} > {D4_MAX}", d4.len());
    assert!(skipped <= 5, "cases skipped {skipped}");
    assert!(
        failures.is_empty(),
        "{what} differs from the oracle ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// All oracle Languages that `Locale.parse` accepts format numeric patterns without D-4.
#[test]
fn locale_language_oracle() {
    let cases = corpus();
    let data = data(&cases);
    let date = Value::Date(parse_iso_date("2026-12-01").unwrap());
    for (lang, ok) in &data.languages {
        let mut s = settings(&data, "site", parse_datetime("2026-12-08 12:00:00"));
        s.lang = lang.clone();
        s.date_format = "dd-MM-yyyy".into();
        let got = format::format_date(&s, &date);
        if *ok {
            assert_eq!(got.unwrap(), "01-12-2026", "{lang}");
        }
    }
}
