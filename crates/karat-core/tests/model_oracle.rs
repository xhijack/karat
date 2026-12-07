//! Konstanta `karat_core::model` dibandingkan dengan keluaran oracle (FR-META-2, docs/m2/meta.md 7.6).
//!
//! Fixture `tests/data/model_constants.oracle.json` dibangkitkan `tests/data/gen_model_constants.py` (bench
//! console, baca saja). Key berawalan `set:` adalah himpunan Python (diekspor terurut) dan dibandingkan sebagai
//! himpunan; selebihnya urutan source harus sama.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::model::*;
use serde_json::Value as Json;
use std::collections::BTreeSet;

fn fixture() -> serde_json::Map<String, Json> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/model_constants.oracle.json");
    let text = std::fs::read_to_string(path).unwrap();
    serde_json::from_str::<Json>(&text)
        .unwrap()
        .as_object()
        .cloned()
        .unwrap()
}

fn list(f: &serde_json::Map<String, Json>, key: &str) -> Vec<String> {
    f.get(key)
        .unwrap_or_else(|| panic!("key {key} tidak ada di fixture"))
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn same_list(f: &serde_json::Map<String, Json>, key: &str, ours: &[&str]) {
    let ours: Vec<String> = ours.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(ours, list(f, key), "{key}");
}

fn same_set(f: &serde_json::Map<String, Json>, key: &str, ours: &[&str]) {
    let n = ours.len();
    let ours: BTreeSet<String> = ours.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(ours.len(), n, "{key}: duplikat");
    let theirs: BTreeSet<String> = list(f, key).into_iter().collect();
    assert_eq!(ours, theirs, "{key}");
}

#[test]
fn daftar_berurutan_sama_dengan_oracle() {
    let f = fixture();
    same_list(&f, "data_fieldtypes", &DATA_FIELDTYPES);
    same_list(&f, "attachment_fieldtypes", &ATTACHMENT_FIELDTYPES);
    same_list(&f, "no_value_fields", &NO_VALUE_FIELDS);
    same_list(&f, "display_fieldtypes", &DISPLAY_FIELDTYPES);
    same_list(&f, "numeric_fieldtypes", &NUMERIC_FIELDTYPES);
    same_list(&f, "data_field_options", &DATA_FIELD_OPTIONS);
    same_list(&f, "default_fields", &DEFAULT_FIELDS);
    same_list(&f, "meta_default_fields", &META_DEFAULT_FIELDS);
    same_list(&f, "child_table_fields", &CHILD_TABLE_FIELDS);
    same_list(&f, "optional_fields", &OPTIONAL_FIELDS);
    same_list(&f, "table_fields", &TABLE_FIELDS);
    same_list(&f, "core_doctypes_list", &CORE_DOCTYPES);
    same_list(&f, "log_types", &LOG_TYPES);
}

#[test]
fn himpunan_sama_dengan_oracle() {
    let f = fixture();
    same_set(&f, "set:float_like_fields", &FLOAT_LIKE_FIELDS);
    same_set(&f, "set:datetime_fields", &DATETIME_FIELDS);
    same_set(&f, "set:special_doctypes", &SPECIAL_DOCTYPES);
    same_set(&f, "set:DOCTYPES_FOR_DOCTYPE", &DOCTYPES_FOR_DOCTYPE);
    same_set(&f, "set:RESERVED_KEYWORDS", &RESERVED_KEYWORDS);
    same_set(&f, "set:query_CORE_DOCTYPES", &QUERY_CORE_DOCTYPES);
}

#[test]
fn std_fields_label_dan_tabel_doctype() {
    let f = fixture();
    let std: Vec<Json> = STD_FIELDS
        .iter()
        .map(|s| {
            let mut m = serde_json::Map::new();
            m.insert("fieldname".into(), Json::from(s.fieldname));
            m.insert("fieldtype".into(), Json::from(s.fieldtype));
            m.insert("label".into(), Json::from(s.label));
            if let Some(o) = s.options {
                m.insert("options".into(), Json::from(o));
            }
            Json::Object(m)
        })
        .collect();
    assert_eq!(Json::Array(std), f["std_fields"]);

    let labels: serde_json::Map<String, Json> = DEFAULT_FIELD_LABELS
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Json::from(*v)))
        .collect();
    assert_eq!(Json::Object(labels), f["DEFAULT_FIELD_LABELS"]);

    let tables: Vec<Json> = DOCTYPE_TABLE_FIELDS
        .iter()
        .map(|(a, b)| Json::from(vec![*a, *b]))
        .collect();
    assert_eq!(Json::Array(tables), f["DOCTYPE_TABLE_FIELDS"]);
}

#[test]
fn fixture_tidak_punya_key_tak_teruji() {
    let f = fixture();
    let tested: BTreeSet<&str> = [
        "data_fieldtypes",
        "attachment_fieldtypes",
        "no_value_fields",
        "display_fieldtypes",
        "numeric_fieldtypes",
        "data_field_options",
        "default_fields",
        "meta_default_fields",
        "child_table_fields",
        "optional_fields",
        "table_fields",
        "core_doctypes_list",
        "log_types",
        "set:float_like_fields",
        "set:datetime_fields",
        "set:special_doctypes",
        "set:DOCTYPES_FOR_DOCTYPE",
        "set:RESERVED_KEYWORDS",
        "set:query_CORE_DOCTYPES",
        "std_fields",
        "DEFAULT_FIELD_LABELS",
        "DOCTYPE_TABLE_FIELDS",
    ]
    .into_iter()
    .collect();
    let keys: BTreeSet<&str> = f.keys().map(String::as_str).collect();
    assert_eq!(keys, tested);
}
